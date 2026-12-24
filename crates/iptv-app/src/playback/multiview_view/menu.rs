//! A tile's menu: a panel at the right edge, vertically centered, over the
//! tiles without dimming them (they stay in view, and a tap on one closes
//! the menu). Its rows are the lists' (`list_rows.rs`): the guide's pitch
//! and type, the focus its light pill with dark text while the keys are
//! shown; the panel is the theme's panel color. Sizes are at full size,
//! scaled with the guide (`scale.rs`): on a TV (× 0.8) the panel is
//! 208 dp wide, 8 dp from the edge, with 40 dp rows.

use crate::kit::i18n::tr;

use iptv_presentation::multiview::{Dialog, TileAction};
use nsh_core::prelude::*;

use super::with_state;
use crate::kit::facts::Kit;
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::scale::Scale;
use crate::stores::multiview::MultiviewStore;
use crate::theme::RESTING_ALPHA;
use crate::tint;

/// The panel's width, its distance from the right edge, the room around
/// its rows and its corners (dp at full size).
pub const PANEL_W: f32 = 260.0;
pub const MARGIN: f32 = 10.0;
const PAD: f32 = 10.0;
const CORNER: f32 = 10.0;
/// The most items a menu has (a failed tile not heard, among two or
/// more that fit).
const ITEMS: usize = 10;

const WHITE: u32 = 0xFFFFFF;

pub fn action_label(action: TileAction) -> &'static str {
    match action {
        TileAction::Retry => tr("Try again"),
        TileAction::Add => tr("Add screen"),
        TileAction::SearchAdd => tr("Search and add"),
        TileAction::Replace => tr("Change channel"),
        TileAction::Pause => tr("Pause"),
        TileAction::Play => tr("Play"),
        TileAction::Listen => tr("Listen to this"),
        TileAction::SoundOff => tr("Sound off"),
        TileAction::SoundOn => tr("Sound on"),
        TileAction::Enlarge => tr("Enlarge screen"),
        TileAction::Reduce => tr("Reduce screen"),
        TileAction::FullScreen => tr("Full screen"),
        TileAction::Remove => tr("Remove screen"),
    }
}

#[derive(Clone, PartialEq)]
struct MenuContent {
    // A replacement can offer the same rows on the same surface.
    tile: (usize, u32, usize, usize),
    items: Vec<TileAction>,
    focus: usize,
    allow_downgrade: bool,
}

impl MenuContent {
    fn label(&self, index: usize) -> &'static str {
        match self.items.get(index).copied() {
            Some(TileAction::Retry) if self.allow_downgrade => tr("Allow HTTPS to HTTP redirects"),
            Some(action) => action_label(action),
            None => "",
        }
    }
}

fn content(store: MultiviewStore) -> Option<MenuContent> {
    let (tile, items, focus) = with_state(store, |state| {
        let Some(Dialog::Options { tile, items, focus }) = state.dialog() else {
            return None;
        };
        let target = state.tiles().get(*tile)?;
        Some((
            (*tile, target.id(), target.surface, target.channel),
            items.clone(),
            *focus,
        ))
    })
    .flatten()?;
    let allow_downgrade =
        items.contains(&TileAction::Retry) && super::tile_allows_downgrade(store, tile.2);
    Some(MenuContent {
        tile,
        items,
        focus,
        allow_downgrade,
    })
}

#[cfg(feature = "mixed-screens")]
pub(crate) mod mixed {
    use super::*;
    use crate::kit::fonts::LIST_ITEM;
    use crate::theme::RADIUS;

    #[derive(Clone, Default, PartialEq, JsObject)]
    pub struct MultiviewMenuFrame {
        pub mount: u32,
        pub version: u32,
        pub labels: Vec<String>,
        pub focused: i32,
        pub row_height: f32,
        pub row_gap: f32,
        pub row_inset: f32,
        pub radius: f32,
        pub text_size: f32,
    }

    #[derive(Clone, Copy)]
    pub(crate) struct Model {
        store: MultiviewStore,
        kit: Kit,
        scale: Scale,
        content: Memo<Option<MenuContent>>,
    }

    #[derive(Clone, PartialEq)]
    pub(crate) struct Projection {
        content: Option<MenuContent>,
        pub(crate) frame: MultiviewMenuFrame,
    }

    impl Model {
        pub(crate) fn mount(store: MultiviewStore, kit: Kit, scale: Scale) -> Self {
            Self {
                store,
                kit,
                scale,
                content: computed(move || content(store)),
            }
        }

        pub(crate) fn visible(self) -> bool {
            self.store.is_open() && !(self.store.hooks().covered)()
        }

        pub(crate) fn project(self) -> Projection {
            let content = self.content.get();
            let gap = self.scale.whole(list_rows::GAP);
            let frame = MultiviewMenuFrame {
                row_height: list_rows::pitch(self.scale, ROW)().0 - 2.0 * gap,
                row_gap: gap,
                row_inset: self.scale.px(list_rows::INSET).0,
                radius: RADIUS,
                text_size: self.scale.text_px(LIST_ITEM).0,
                focused: content
                    .as_ref()
                    .filter(|_| self.kit.keys_shown())
                    .map_or(-1, |menu| menu.focus as i32),
                labels: content.as_ref().map_or_else(Vec::new, |menu| {
                    (0..menu.items.len())
                        .map(|i| menu.label(i).to_owned())
                        .collect()
                }),
                ..MultiviewMenuFrame::default()
            };
            Projection { content, frame }
        }
    }

    impl Projection {
        pub(crate) fn resolve(&self, index: usize) -> Option<impl FnOnce(Model) -> bool + use<>> {
            self.content.as_ref()?.items.get(index)?;
            Some(move |model: Model| {
                (model.store.hooks().choose)(index);
                true
            })
        }
    }
}

pub(crate) fn rows(store: MultiviewStore, kit: Kit, size: Scale) -> Vec<AnyElement> {
    let content = computed(move || content(store));
    let item = move |i: usize| {
        let offered = move || content.with(|c| c.as_ref().is_some_and(|c| i < c.items.len()));
        let mark = move || {
            Mark::of(
                kit.keys_shown() && content.with(|c| c.as_ref().is_some_and(|c| c.focus == i)),
                false,
            )
        };
        when(offered, move || {
            list_rows::row(size, ROW, mark)
                .role(AccessibilityRole::Menuitem)
                .hover(|s| s.bg(tint(WHITE, RESTING_ALPHA)))
                .on_press(move || (store.hooks().choose)(i))
                .child(
                    list_rows::name(size, move || {
                        content.with(|c| c.as_ref().map_or("", |menu| menu.label(i)))
                    })
                    .text_color(move || mark().text()),
                )
        })
    };
    (0..ITEMS).map(|i| item(i).into_element()).collect()
}

pub fn panel(kit: Kit, rows: impl FnOnce(Scale) -> Vec<AnyElement>) -> View {
    let size = Scale::new();
    let style = crate::kit::presentation::finish();
    // A band down the right edge that takes no presses itself: beside the
    // panel they reach the tiles.
    view()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .right(move || size.px(MARGIN))
        .justify_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .test_id("multiview-menu")
                .w(move || size.px(PANEL_W))
                .p(move || size.px(PAD))
                .rounded(move || size.px(style.radius(CORNER)))
                .bg(move || rgb(style.panel(kit.with_theme(|t| t.background.panel))))
                .pointer_events(PointerEvents::Auto)
                // Between the rows: nothing (not the tile under it).
                .on_press(|| {})
                .children(rows(size)),
        )
}
