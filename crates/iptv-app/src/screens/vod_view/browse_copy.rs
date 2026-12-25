//! VOD browse controls and copy transport for opt-in `mixed-screens`.
//!
//! Projects non-virtualized browse controls (navigation rail, category heading,
//! source switcher, search/sort tools) and localized empty/heading copy into one
//! typed `Renderer<VodBrowseFrame>`, optionally replacing the native grid with
//! a focus-aligned shelf. Rust retains the fallback grid, virtualized category
//! lists, search input, VOD detail, and business policy.

use std::cell::Cell;

#[cfg(feature = "mixed-screens")]
use iptv_core::vod::{Card, Key, Kind, Sort};
#[cfg(feature = "mixed-screens")]
use iptv_presentation::browse::RailItem;
#[cfg(feature = "mixed-screens")]
use iptv_presentation::vod::{CatalogGroup, Control, EmptyAction};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

#[cfg(feature = "mixed-screens")]
use crate::kit::facts::{Kit, TouchHook};
#[cfg(feature = "mixed-screens")]
use crate::kit::i18n::tr;
use crate::kit::navigation_rail::{self, RailFrame};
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
/// The panel's items ([`navigation_rail::ITEMS`]) take the commands from here.
#[cfg(feature = "mixed-screens")]
pub(crate) const ACTION_RAIL: u32 = 10;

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

/// A page of [`VodBrowseFrame::rail`] as earlier screens read it.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct VodBrowseTab {
    pub id: String,
    pub label: String,
    pub icon: ImageSrc,
    pub selected: bool,
    pub focused: bool,
    pub action: u32,
}

#[cfg(feature = "mixed-screens")]
fn earlier_tabs(rail: &RailFrame) -> Vec<VodBrowseTab> {
    rail.rows
        .iter()
        .filter_map(|row| {
            let index = row.action.checked_sub(ACTION_RAIL)?;
            let id = match navigation_rail::ITEMS.get(index as usize)? {
                RailItem::Tv => "vod-nav-live",
                RailItem::Sports => "vod-nav-sports",
                RailItem::Movies => "vod-nav-movies",
                RailItem::Shows => "vod-nav-shows",
                RailItem::Recordings => "vod-nav-recordings",
                _ => return None,
            };
            Some(VodBrowseTab {
                id: id.to_owned(),
                label: row.label.clone(),
                icon: row.icon.clone(),
                selected: row.selected,
                focused: row.focused,
                action: row.action,
            })
        })
        .collect()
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

/// A category of the screen, `Continue watching` and all titles first.
#[derive(Clone, Debug, PartialEq, Eq, JsObject)]
pub struct VodBrowseGroup {
    pub label: String,
    pub selected: bool,
    pub action: u32,
}

/// Every title by its place, for a page that scrolls posters by itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, JsObject)]
pub struct VodBrowseGrid {
    /// Stamps the requests for other titles. They outlive a frame.
    pub version: u32,
    /// Titles in a row, as Up and Down count them. 0 without a grid.
    pub columns: u32,
    /// The place of the first of `titles`.
    pub first: u32,
    pub titles: Vec<VodBrowseTitle>,
    /// The place of the selected title, if any.
    pub focus: Option<u32>,
    pub groups: Vec<VodBrowseGroup>,
}

#[derive(Clone, Debug, PartialEq, Eq, JsObject)]
pub struct VodBrowseTitle {
    pub card: VodBrowseCard,
    /// The year and the rating, as far as the provider gave them.
    pub note: String,
    /// Names the title for `NativeVodPoster`. 0 without a poster.
    pub poster: u32,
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
    /// `rail.expanded`. It stays for the rollback bundle, which reads it.
    pub nav_expanded: bool,
    pub nav_width: f32,
    /// The pages of `rail`. They stay for the rollback bundle, which reads them.
    pub tabs: Vec<VodBrowseTab>,
    pub rail: RailFrame,
    pub tools: Vec<VodBrowseTool>,
    pub catalog: Vec<VodBrowseCard>,
    pub catalog_offset: u32,
    pub catalog_total: u32,
    pub has_more: bool,
    pub columns: u32,
    pub previous_page: u32,
    pub next_page: u32,
    pub is_series: bool,
    pub loading: bool,
    pub empty: bool,
    pub search_visible: bool,
    pub category_focused: bool,
    pub retry_focused: bool,
    pub empty_focused: bool,
    pub hero_title: String,
    pub hero_metadata: String,
    pub status: String,
    pub empty_text: String,
    pub empty_label: String,
    pub retry_label: String,
    pub load_more_label: String,
    pub previous_category: u32,
    pub next_category: u32,
    pub retry_action: u32,
    pub empty_action: u32,
    pub load_more_action: u32,
    pub grid: VodBrowseGrid,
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
            close_icon: ui_kit::back_chevron(),
            close_action: 0,
            nav_expanded: false,
            nav_width: navigation_rail::RAIL_W,
            tabs: Vec::new(),
            rail: RailFrame::default(),
            tools: Vec::new(),
            catalog: Vec::new(),
            catalog_offset: 0,
            catalog_total: 0,
            has_more: false,
            columns: 0,
            previous_page: 0,
            next_page: 0,
            is_series: false,
            loading: false,
            empty: false,
            search_visible: false,
            category_focused: false,
            retry_focused: false,
            empty_focused: false,
            hero_title: String::new(),
            hero_metadata: String::new(),
            status: String::new(),
            empty_text: String::new(),
            empty_label: String::new(),
            retry_label: String::new(),
            load_more_label: String::new(),
            previous_category: 0,
            next_category: 0,
            retry_action: 0,
            empty_action: 0,
            load_more_action: 0,
            grid: VodBrowseGrid::default(),
        }
    }
}

#[cfg(feature = "mixed-screens")]
const PAGE_SIZE: usize = 6;
#[cfg(feature = "mixed-screens")]
const ACTION_CARD_BASE: u32 = 100;
#[cfg(feature = "mixed-screens")]
const ACTION_PREVIOUS_PAGE: u32 = 20;
#[cfg(feature = "mixed-screens")]
const ACTION_NEXT_PAGE: u32 = 21;
#[cfg(feature = "mixed-screens")]
const PREVIOUS_CATEGORY: u32 = 22;
#[cfg(feature = "mixed-screens")]
const NEXT_CATEGORY: u32 = 23;
#[cfg(feature = "mixed-screens")]
const RETRY: u32 = 24;
#[cfg(feature = "mixed-screens")]
const EMPTY: u32 = 25;
#[cfg(feature = "mixed-screens")]
const LOAD_MORE: u32 = 26;
#[cfg(feature = "mixed-screens")]
const TITLES_FROM: u32 = 1_000;
#[cfg(feature = "mixed-screens")]
const GROUPS_FROM: u32 = 1_000_000;
/// The titles a grid holds at a time: a few screens of posters.
#[cfg(feature = "mixed-screens")]
pub(crate) const GRID: usize = 72;

/// A title's name for its poster. It says nothing about the title, and no other
/// title at that place answers to it.
#[cfg(feature = "mixed-screens")]
fn poster_name(card: &Card) -> u32 {
    use std::hash::{Hash, Hasher};
    if card.poster.as_ref().is_none_or(|poster| poster.is_empty()) {
        return 0;
    }
    let mut hash = std::hash::DefaultHasher::new();
    (card.key.source, card.key.kind == Kind::Series, &card.key.id).hash(&mut hash);
    card.poster.hash(&mut hash);
    (hash.finish() as u32).max(1)
}

// Keep the exact category and playlist targets in Rust. A replacement with
// the same label must retire the command even when the page is empty.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, PartialEq, Eq)]
struct ScreenOffers {
    previous: Option<CatalogGroup>,
    next: Option<CatalogGroup>,
    retry: bool,
    empty: Option<EmptyAction>,
    // Retry and Refresh now act on all of these: a changed set retires both.
    import_targets: Vec<i64>,
    more_at: Option<usize>,
}

#[cfg(feature = "mixed-screens")]
fn group(store: VodStore, index: usize) -> Option<CatalogGroup> {
    match index {
        0 => Some(CatalogGroup::ContinueWatching),
        1 => Some(CatalogGroup::All),
        _ => store
            .category_at(index)
            .map(|category| CatalogGroup::Category {
                source: category.source,
                id: category.id,
            }),
    }
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy, PartialEq, Eq)]
struct ShelfPage {
    columns: usize,
    previous: bool,
    next: bool,
}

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

#[cfg(feature = "mixed-screens")]
#[derive(Clone, PartialEq, Eq)]
struct GridTitle {
    entry: CatalogEntry,
    note: String,
    /// The address stays here. The page gets the name.
    poster: Option<String>,
    poster_name: u32,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, PartialEq, Eq)]
struct Grid {
    columns: usize,
    first: usize,
    entries: Vec<GridTitle>,
    groups: Vec<(CatalogGroup, String)>,
}

/// Semantic command projection for VOD browse controls. Focus and paint-only
/// visual highlights are excluded here and applied in `paint()` so pointer
/// presses survive keyboard-to-pointer focus changes without retiring the stamp.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct BrowseProjection {
    catalog: Vec<CatalogEntry>,
    shelf: Option<ShelfPage>,
    screen: Option<ScreenOffers>,
    grid: Option<Grid>,
    generation: u64,
    authorization_intent: u64,
    kind: Kind,
    one_pane: bool,
    shows_navigation: bool,
    shows_categories: bool,
    back_controls: bool,
    destinations: Vec<RailItem>,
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
    shelf: Option<Memo<bool>>,
    full_screen: Option<Memo<bool>>,
    posters: Option<Memo<bool>>,
    first: Signal<usize>,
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
            shelf: None,
            full_screen: None,
            posters: None,
            first: signal(0),
            kit,
            size,
            covered,
            touch: None,
        }
    }

    pub(crate) fn with_shelf(self, shelf: Memo<bool>) -> Self {
        Self {
            shelf: Some(shelf),
            ..self
        }
    }

    pub(crate) fn with_full_screen(self, full: Memo<bool>) -> Self {
        Self {
            full_screen: Some(full),
            ..self
        }
    }

    /// Whether the page scrolls every title itself.
    pub(crate) fn with_posters(self, posters: Memo<bool>) -> Self {
        Self {
            posters: Some(posters),
            ..self
        }
    }

    /// Hold the titles from `first` on. Near the last one the list grows, as it
    /// does for Down on the last row. Selection and playback stay.
    pub(crate) fn show_titles(self, first: usize) {
        let (len, columns, more) = self
            .catalog
            .with_untracked(|c| (c.cards_len, c.columns, c.has_more));
        let first = first.min(len.saturating_sub(1));
        self.first.set(first - first % columns);
        if more && first + GRID >= len && !untracked(|| self.store.chrome().can_retry) {
            self.store.load_more_if_idle();
        }
    }

    fn entry(self, index: usize, action: u32) -> Option<(CatalogEntry, Card)> {
        let card = self.store.card_at(index)?;
        if card.key.kind == Kind::Episode {
            return None;
        }
        let seconds = |ms: u64| u32::try_from(ms / 1000).ok();
        let entry = CatalogEntry {
            index,
            card: VodBrowseCard {
                title: card.name.clone(),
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
                action,
            },
            key: card.key.clone(),
        };
        Some((entry, card))
    }

    fn grid(self, catalog: &VodCatalogView, kind: Kind) -> Grid {
        let columns = catalog.columns;
        // A shorter list may have ended before the titles held so far.
        let last = catalog.cards_len.saturating_sub(1);
        let first = self.first.get().min(last - last % columns);
        Grid {
            columns,
            first,
            entries: (first..catalog.cards_len)
                .take(GRID)
                .filter_map(|index| {
                    let (entry, card) = self.entry(index, TITLES_FROM + (index - first) as u32)?;
                    let year = card.year.map(|year| year.to_string());
                    let rating = card
                        .rating_x10
                        .filter(|&rating| rating > 0)
                        .map(|rating| format!("★ {:.1}", f32::from(rating) / 10.0));
                    let note: Vec<_> = year.into_iter().chain(rating).collect();
                    Some(GridTitle {
                        entry,
                        note: note.join("  ·  "),
                        poster_name: poster_name(&card),
                        poster: card.poster,
                    })
                })
                .collect(),
            groups: (0..catalog.category_count)
                .filter_map(|at| {
                    let label = match at {
                        0 => tr("Continue watching").to_owned(),
                        1 => all_label(kind).to_owned(),
                        _ => self.store.category_at(at)?.name,
                    };
                    Some((group(self.store, at)?, label))
                })
                .collect(),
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
        let page: Vec<_> = (start..catalog.cards_len)
            .take(PAGE_SIZE)
            .filter_map(|index| Some(self.entry(index, card_action(index))?.0))
            .collect();
        // Only a complete native page can replace the grid. During layout
        // changes wait for the shelf's column count before offering movement.
        let ready = !chrome.busy && matches!(catalog.columns, 2 | 3);
        let full = self.full_screen.is_some_and(|enabled| enabled.get());
        let screen = full.then(|| {
            let at = catalog.chosen_category_index;
            ScreenOffers {
                previous: (!chrome.one_pane && at > 0)
                    .then(|| group(self.store, at - 1))
                    .flatten(),
                next: (!chrome.one_pane && at + 1 < catalog.category_count)
                    .then(|| group(self.store, at + 1))
                    .flatten(),
                retry: chrome.can_retry,
                empty: chrome.empty_action,
                import_targets: chrome.import_targets,
                more_at: (!chrome.busy && catalog.has_more).then_some(catalog.cards_len),
            }
        });
        let shelf = ((full || self.shelf.is_some_and(|enabled| enabled.get()))
            && catalog.focused_index.is_some()
            && !page.is_empty()
            && page.len() == (catalog.cards_len - start).min(PAGE_SIZE)
            && page.iter().all(|entry| entry.key.kind == chrome.kind))
        .then_some(ShelfPage {
            columns: if catalog.columns == 2 { 2 } else { 3 },
            previous: ready && start > 0,
            next: ready && start + PAGE_SIZE < catalog.cards_len,
        });
        let grid = (full && self.posters.is_some_and(|posters| posters.get()))
            .then(|| self.grid(&catalog, chrome.kind));
        BrowseProjection {
            screen,
            grid,
            shelf,
            catalog: page,
            generation: catalog.generation,
            authorization_intent: self.store.authorization_intent(),
            kind: chrome.kind,
            one_pane: chrome.one_pane,
            shows_navigation: full || chrome.shows_navigation,
            shows_categories: (full && !chrome.one_pane) || chrome.shows_categories,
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
        let mut frame = VodBrowseFrame {
            surface,
            mount,
            version,
            text: heading,
            source_label,
            font_size: f32::from_bits(p.font_size_bits),
            touch_size: ui_kit::TOUCH * scale,
            radius: theme::RADIUS * scale,
            scale,
            action: ACTION_OPEN_CATEGORIES,
            source_action: ACTION_CYCLE_SOURCE,
            close_label: tr("Close").to_owned(),
            close_action: ACTION_CLOSE,
            tools,
            catalog: p.catalog.iter().map(|entry| entry.card.clone()).collect(),
            catalog_offset: p.catalog.first().map_or(0, |entry| entry.index as u32),
            columns: p.shelf.map_or(0, |page| page.columns as u32),
            previous_page: if p.shelf.is_some_and(|page| page.previous) {
                ACTION_PREVIOUS_PAGE
            } else {
                0
            },
            next_page: if p.shelf.is_some_and(|page| page.next) {
                ACTION_NEXT_PAGE
            } else {
                0
            },
            is_series: p.kind == Kind::Series,
            ..VodBrowseFrame::default()
        };
        if let Some(screen) = &p.screen {
            frame.part = Part::Screen.tag().to_owned();
            frame.search_visible = p.search_visible;
            frame.retry_label = tr("Retry").to_owned();
            frame.load_more_label = tr("Load more").to_owned();
            if !p.back_controls {
                frame.close_action = 0;
            }
            if p.one_pane {
                frame.action = 0;
                frame.source_action = 0;
            }
            if screen.previous.is_some() {
                frame.previous_category = PREVIOUS_CATEGORY;
            }
            if screen.next.is_some() {
                frame.next_category = NEXT_CATEGORY;
            }
            if screen.retry {
                frame.retry_action = RETRY;
            }
            if screen.more_at.is_some() {
                frame.load_more_action = LOAD_MORE;
            }
            if let Some(grid) = &p.grid {
                frame.grid = VodBrowseGrid {
                    version: 0,
                    columns: grid.columns as u32,
                    first: grid.first as u32,
                    titles: grid
                        .entries
                        .iter()
                        .map(|title| VodBrowseTitle {
                            card: title.entry.card.clone(),
                            note: title.note.clone(),
                            poster: title.poster_name,
                        })
                        .collect(),
                    focus: None,
                    groups: (GROUPS_FROM..)
                        .zip(&grid.groups)
                        .enumerate()
                        .map(|(at, (action, (_, label)))| VodBrowseGroup {
                            label: label.clone(),
                            selected: at == p.chosen_category_index,
                            action,
                        })
                        .collect(),
                };
            }
            if let Some(action) = screen.empty {
                frame.empty_action = EMPTY;
                frame.empty_label = super::empty::label(action).to_owned();
            }
        }
        frame
    }

    pub(crate) fn paint(self, frame: &mut VodBrowseFrame) {
        let chrome = self.store.chrome();
        if frame.part == Part::Screen.tag() {
            frame.loading = chrome.busy;
            frame.status = super::format_status(chrome.status);
            frame.empty = chrome.show_empty;
            if chrome.show_empty {
                frame.empty_text = super::empty::message(chrome.empty_state, chrome.kind);
            }
            frame.category_focused =
                matches!(chrome.control, Control::Category | Control::Continue);
            frame.retry_focused = chrome.control == Control::Retry;
            frame.empty_focused = chrome.control == Control::Catalog && frame.empty_action != 0;
            let hero = self.store.hero();
            frame.hero_metadata = super::browser::hero_metadata(&hero);
            frame.hero_title = hero.card.map(|card| card.name).unwrap_or_default();
        }
        let expanded = chrome.control == Control::Navigation && !chrome.one_pane;
        frame.nav_expanded = expanded;
        frame.nav_width = navigation_rail::width(expanded);
        frame.show_close = self.kit.back_controls();
        frame.rail = RailFrame::of(
            self.kit,
            self.size,
            &chrome.destinations,
            expanded,
            super::browser::rail_item_height(self.store, self.kit),
            |item| super::browser::rail_focused(self.store, self.kit, item),
            |item| super::browser::rail_selected(self.store, item),
        );
        for row in &mut frame.rail.rows {
            row.action += ACTION_RAIL;
        }
        frame.tabs = earlier_tabs(&frame.rail);
        frame.panel_bg = format!("#{:06X}", self.kit.with_theme(|t| t.background.panel));
        frame.source_focused = chrome.control == Control::Source;
        // Appending off-page results need not retire unrelated commands.
        let focused = self.catalog.with(|catalog| {
            frame.catalog_total = catalog.cards_len as u32;
            frame.has_more = catalog.has_more;
            frame.grid.focus = catalog
                .focused_index
                .filter(|_| frame.grid.columns != 0)
                .map(|at| at as u32);
            catalog.focused_index.map(card_action)
        });
        let first = frame.grid.first;
        for (place, title) in (first..).zip(&mut frame.grid.titles) {
            title.card.focused =
                chrome.control == Control::Catalog && Some(place) == frame.grid.focus;
        }
        for card in &mut frame.catalog {
            card.focused = chrome.control == Control::Catalog && Some(card.action) == focused;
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
            BrowseAction::Category(group) => {
                notify();
                self.store.choose_category_group(group);
                true
            }
            BrowseAction::Retry => {
                notify();
                self.store.retry();
                true
            }
            BrowseAction::Empty(target) => {
                if self.store.chrome().empty_action != Some(target) {
                    return false;
                }
                notify();
                self.store.run_empty_action();
                true
            }
            BrowseAction::LoadMore => {
                notify();
                self.store.load_more_if_idle();
                true
            }
            BrowseAction::Page(direction) => {
                let columns = self.catalog.with_untracked(|catalog| catalog.columns);
                if self.store.chrome().busy
                    || !matches!(columns, 2 | 3)
                    || !(self.shelf.is_some_and(|enabled| enabled.get_untracked())
                        || self
                            .full_screen
                            .is_some_and(|enabled| enabled.get_untracked()))
                {
                    return false;
                }
                // Use native navigation for partial rows and edge prefetch,
                // while exposing only the final focus to preview effects.
                batch(|| {
                    notify();
                    self.store.set_control(Control::Catalog);
                    for _ in 0..PAGE_SIZE / columns {
                        self.store.key(direction);
                    }
                });
                true
            }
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
                if !self.store.chrome().shows_categories
                    && !self
                        .full_screen
                        .is_some_and(|enabled| enabled.get_untracked())
                {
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
    Category(CatalogGroup),
    Empty(EmptyAction),
    Retry,
    LoadMore,
    Page(iptv_nav::Action),
    Select { index: usize, key: Key },
    Close,
    Destination(RailItem),
    OpenCategories,
    CycleSource,
    Search,
    Sort,
}

#[cfg(feature = "mixed-screens")]
impl BrowseProjection {
    /// The poster `name` at `place`, while that title is still there.
    pub(crate) fn poster(&self, place: usize, name: u32) -> Option<(Key, String)> {
        let title = self
            .grid
            .iter()
            .flat_map(|grid| &grid.entries)
            .find(|title| title.entry.index == place && title.poster_name == name)?;
        Some((title.entry.key.clone(), title.poster.clone()?))
    }

    pub(crate) fn resolve(&self, action: u32) -> Option<impl FnOnce(BrowseModel) -> bool + use<>> {
        let resolved = match action {
            ACTION_CLOSE if self.shows_navigation && self.back_controls => BrowseAction::Close,
            ACTION_OPEN_CATEGORIES if !self.one_pane => BrowseAction::OpenCategories,
            ACTION_CYCLE_SOURCE if self.shows_categories => BrowseAction::CycleSource,
            ACTION_SEARCH => BrowseAction::Search,
            ACTION_SORT => BrowseAction::Sort,
            PREVIOUS_CATEGORY => BrowseAction::Category(self.screen.as_ref()?.previous.clone()?),
            NEXT_CATEGORY => BrowseAction::Category(self.screen.as_ref()?.next.clone()?),
            EMPTY => BrowseAction::Empty(self.screen.as_ref()?.empty?),
            RETRY if self.screen.as_ref()?.retry => BrowseAction::Retry,
            LOAD_MORE if self.screen.as_ref()?.more_at.is_some() => BrowseAction::LoadMore,
            ACTION_PREVIOUS_PAGE if self.shelf?.previous => {
                BrowseAction::Page(iptv_nav::Action::MoveUp)
            }
            ACTION_NEXT_PAGE if self.shelf?.next => BrowseAction::Page(iptv_nav::Action::MoveDown),
            code if code >= GROUPS_FROM => {
                let at = (code - GROUPS_FROM) as usize;
                BrowseAction::Category(self.grid.as_ref()?.groups.get(at)?.0.clone())
            }
            code if code >= ACTION_CARD_BASE => {
                let titles = self.grid.iter().flat_map(|grid| &grid.entries);
                let entry = self
                    .catalog
                    .iter()
                    .chain(titles.map(|title| &title.entry))
                    .find(|entry| entry.card.action == code)?;
                BrowseAction::Select {
                    index: entry.index,
                    key: entry.key.clone(),
                }
            }
            code => {
                let dest = *navigation_rail::ITEMS.get(code.checked_sub(ACTION_RAIL)? as usize)?;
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
    #[cfg(feature = "mixed-screens")]
    Shelf,
    #[cfg(feature = "mixed-screens")]
    Screen,
}

impl Part {
    fn frame(self, mut frame: VodBrowseFrame) -> VodBrowseFrame {
        frame.part = self.tag().to_owned();
        #[cfg(feature = "mixed-screens")]
        if matches!(self, Self::Shelf | Self::Screen) {
            return frame;
        }
        frame.previous_page = 0;
        frame.next_page = 0;
        // API3 renders the cards in Tools. Give them to just one mount.
        if !matches!(self, Self::Tools) || frame.columns != 0 {
            frame.catalog.clear();
        }
        frame
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Heading => "heading",
            Self::Navigation => "navigation",
            Self::Source => "source",
            Self::Tools => "tools",
            #[cfg(feature = "mixed-screens")]
            Self::Shelf => "shelf",
            #[cfg(feature = "mixed-screens")]
            Self::Screen => "screen",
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

    #[cfg(feature = "mixed-screens")]
    pub(super) fn has_renderer(self) -> bool {
        self.renderer.is_some() && self.controls.is_some()
    }

    #[cfg(feature = "mixed-screens")]
    pub(super) fn screen_visible(self) -> bool {
        self.controls
            .is_some_and(|controls| controls.with(|frame| frame.part == Part::Screen.tag()))
    }

    #[cfg(feature = "mixed-screens")]
    pub(super) fn scrolls_posters(self) -> bool {
        self.controls
            .is_some_and(|controls| controls.with_untracked(|frame| frame.grid.columns != 0))
    }

    #[cfg(feature = "mixed-screens")]
    pub(super) fn shelf_visible(self) -> bool {
        self.renderer
            .is_some_and(|renderer| renderer.get().is_some())
            && self
                .controls
                .is_some_and(|controls| controls.with(|frame| frame.columns != 0))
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
                let frame = computed(move || part.frame(controls.get()));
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
        #[cfg(all(patina_embedded_ui, not(test)))]
        let native = view;
        #[cfg(any(test, not(patina_embedded_ui)))]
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

#[cfg(all(test, feature = "mixed-screens"))]
mod tests {
    use super::*;

    #[test]
    fn browse_catalog_belongs_to_one_renderer_part() {
        let mut frame = VodBrowseFrame {
            catalog: vec![VodBrowseCard {
                title: "Generated film".into(),
                is_series: false,
                focused: true,
                position_secs: None,
                duration_secs: None,
                completed: false,
                action: card_action(0),
            }],
            ..VodBrowseFrame::default()
        };
        assert_eq!(Part::Tools.frame(frame.clone()).catalog.len(), 1);
        assert!(Part::Heading.frame(frame.clone()).catalog.is_empty());
        frame.columns = 3;
        frame.next_page = ACTION_NEXT_PAGE;
        let tools = Part::Tools.frame(frame.clone());
        assert!(tools.catalog.is_empty());
        assert_eq!(tools.next_page, 0);
        let shelf = Part::Shelf.frame(frame);
        assert_eq!(shelf.part, "shelf");
        assert_eq!(shelf.catalog.len(), 1);
        assert_eq!(shelf.next_page, ACTION_NEXT_PAGE);
    }
}
