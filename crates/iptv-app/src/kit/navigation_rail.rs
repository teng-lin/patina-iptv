//! Patina's left panel: its items, sizes and colors, for every page that shows it
//! (Live TV, Sports, Movies and Shows).

use iptv_presentation::browse::RailItem;
use nsh_core::{element::ImageSrc, prelude::*};

use crate::kit::{
    facts::{Kit, TouchHook},
    fonts::LIST_ITEM,
    i18n::tr,
    scale::Scale,
};
use crate::theme::{FOCUSED_CELL, FOCUSED_TEXT, RADIUS, TEXT_SECONDARY_ALPHA};
use crate::tint;

const WHITE: u32 = 0xFFFFFF;
/// Width with icons only, and with labels.
pub const RAIL_W: f32 = 56.0;
pub(crate) const RAIL_OPEN_W: f32 = 248.0;
pub(crate) const ITEM_H: f32 = 44.0;
pub(crate) const ICON: f32 = 22.0;
pub(crate) const ITEM_MARGIN: f32 = 2.0;
pub(crate) const ITEM_PADDING: f32 = 11.0;
pub(crate) const ITEM_GAP: f32 = 10.0;
pub(crate) const ITEM_SIDE_MARGIN: f32 = 6.0;

/// The least a row shrinks to on a phone, whose rail scrolls instead.
const PHONE_ITEM_H: f32 = 36.0;

/// Whether the rows above Settings scroll. A phone on its side has room for
/// about four beside its header, and Settings must not leave the screen.
pub(crate) fn scrolls() -> bool {
    crate::kit::scale::phone()
}

/// A row's height in a rail with `available` points for `items`.
pub(crate) fn item_height(available: f32, items: &[RailItem], expanded: bool) -> f32 {
    if scrolls() {
        let sports = items.iter().any(|&item| touch_sports(item, expanded));
        phone_item_height(available, items.len(), sports)
    } else {
        item_height_for(available, items.len())
    }
}

/// Rows that all fit, else rows of which one shows by half above Settings:
/// the sign that the list scrolls. `sports` is a button of its own height
/// among them.
fn phone_item_height(available: f32, count: usize, sports: bool) -> f32 {
    let height = |rows: f32| {
        let (room, rows) = if sports {
            let button = super::ui_kit::TOUCH + ITEM_MARGIN * 2.0;
            (available - button, rows - 1.0)
        } else {
            (available, rows)
        };
        room / rows - ITEM_MARGIN * 2.0
    };
    let all = height(count.max(2) as f32);
    if all >= PHONE_ITEM_H {
        return all.min(ITEM_H);
    }
    (2..count)
        .rev()
        .map(|rows| height(rows as f32 + 0.5))
        .find(|height| (PHONE_ITEM_H..=super::ui_kit::TOUCH).contains(height))
        .unwrap_or(PHONE_ITEM_H)
}

/// Above and below the items.
pub(crate) const PADDING_Y: f32 = 8.0;

/// Every item a panel can have, in order. A command names an item by its place
/// here, which stays when the shown items change.
pub(crate) const ITEMS: [RailItem; 9] = [
    RailItem::Search,
    RailItem::Tv,
    RailItem::Sports,
    RailItem::Movies,
    RailItem::Shows,
    RailItem::Continue,
    RailItem::Recent,
    RailItem::Recordings,
    RailItem::Settings,
];

/// The panel's width with icons only, and with labels.
pub(crate) fn width(expanded: bool) -> f32 {
    if expanded {
        RAIL_W + (RAIL_OPEN_W - RAIL_W) * crate::kit::scale::now()
    } else {
        RAIL_W
    }
}

/// The height of each of `items` under `above` pixels of other content.
pub(crate) fn item_height_below(above: f32, items: &[RailItem], expanded: bool) -> f32 {
    // Background recorder startup can mount the main window while it has no
    // surface. Keep the hit targets usable when that window is shown.
    let height = crate::kit::viewport::size().height.0;
    if height <= 0.0 {
        return ITEM_H;
    }
    let inset = safe_area();
    let available = height - above - inset.top.0 - inset.bottom.0 - 2.0 * PADDING_Y;
    item_height(available.max(0.0), items, expanded)
}

pub(crate) fn item_height_for(available: f32, count: usize) -> f32 {
    let count = count.max(1) as f32;
    (available / count - ITEM_MARGIN * 2.0).clamp(0.0, ITEM_H)
}

pub(crate) fn label(item: RailItem) -> &'static str {
    match item {
        RailItem::Search => tr("Search"),
        RailItem::Tv => tr("Live TV"),
        RailItem::Sports => tr("Sports hub"),
        RailItem::Continue => tr("Continue watching"),
        RailItem::Recent => tr("Recently added"),
        RailItem::Movies => tr("Movies"),
        RailItem::Shows => tr("Shows"),
        RailItem::Recordings => tr("Recordings"),
        RailItem::Settings => tr("Settings"),
    }
}

/// A 24-unit line drawing in the text color.
pub(crate) fn icon(item: RailItem) -> ImageSrc {
    crate::kit::ui_kit::icons::rail(item)
}

pub(crate) fn item_color(kit: Kit, focused: bool, selected: bool) -> Rgba {
    if focused {
        rgb(FOCUSED_TEXT)
    } else if selected {
        rgb(kit.with_theme(|t| t.accent.light))
    } else {
        tint(WHITE, TEXT_SECONDARY_ALPHA)
    }
}

pub(crate) fn text_size(size: Scale, height: f32) -> Points {
    let room = height * 0.8 / font_scale().max(1.0);
    px(size.text_px(LIST_ITEM).0.min(room))
}

pub(crate) fn touch_sports(item: RailItem, expanded: bool) -> bool {
    item == RailItem::Sports && !expanded && super::ui_kit::touch_surface()
}

pub(crate) fn button_height(height: f32, touch_sports: bool) -> f32 {
    if touch_sports {
        height.max(super::ui_kit::TOUCH)
    } else {
        height
    }
}

pub(crate) fn side_margin(touch_sports: bool) -> f32 {
    if touch_sports {
        (RAIL_W - super::ui_kit::TOUCH) / 2.0
    } else {
        ITEM_SIDE_MARGIN
    }
}

pub(crate) struct ItemState<V, E, F, S, H> {
    pub visible: V,
    pub expanded: E,
    pub focused: F,
    pub selected: S,
    pub height: H,
}

pub(crate) fn item_button(
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    item: RailItem,
    state: ItemState<
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> f32 + Copy + 'static,
    >,
    press: impl Fn() + 'static,
) -> View {
    let ItemState {
        visible,
        expanded,
        focused,
        selected,
        height,
    } = state;
    let touch_sports = move || touch_sports(item, expanded());
    let color = move || item_color(kit, focused(), selected());
    view()
        .role(AccessibilityRole::Tab)
        .accessibility_elements_hidden(move || !visible())
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..Default::default()
        })
        .h(move || {
            px(if visible() {
                button_height(height(), touch_sports())
            } else {
                0.0
            })
        })
        .mx(move || px(side_margin(touch_sports())))
        .my(move || px(if visible() { ITEM_MARGIN } else { 0.0 }))
        .px(px(ITEM_PADDING))
        .flex_row()
        .items_center()
        .gap(move || size.px(ITEM_GAP))
        .rounded(px(RADIUS))
        .overflow_hidden()
        .bg(move || {
            if focused() {
                rgb(FOCUSED_CELL)
            } else {
                tint(WHITE, 0)
            }
        })
        .label(move || label(item))
        .on_press(move || {
            touch.notify();
            press();
        })
        .child(
            svg(icon(item))
                .size(move || px(height().min(ICON)))
                .flex_shrink_0()
                .text_color(color),
        )
        .child(
            text(move || label(item))
                .flex_1()
                .number_of_lines(1)
                .text_overflow(nsh_core::EllipsizeMode::Tail)
                .font_family(crate::kit::fonts::SANS)
                .accessibility_elements_hidden(move || !expanded())
                .opacity(move || if expanded() { 1.0_f32 } else { 0.0 })
                .text_size(move || text_size(size, height()))
                .text_color(color),
        )
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct RailRow {
    pub action: u32,
    pub label: String,
    pub icon: ImageSrc,
    pub bottom: bool,
    /// A page of the app, not Search, Settings or a shelf of titles.
    pub section: bool,
    pub focused: bool,
    pub selected: bool,
    pub color: String,
    pub background: String,
    pub height: f32,
    pub side_margin: f32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RailFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub destination: u32,
    pub can_navigate: bool,
    pub expanded: bool,
    /// On a phone the rows above Settings scroll.
    pub scrolls: bool,
    pub gap: f32,
    pub margin: f32,
    pub padding: f32,
    pub radius: f32,
    pub icon_size: f32,
    pub text_size: f32,
    pub font_family: String,
    pub rows: Vec<RailRow>,
}

#[cfg(feature = "mixed-screens")]
impl RailFrame {
    /// The panel as a page's TypeScript draws it.
    pub(crate) fn of(
        kit: Kit,
        size: Scale,
        items: &[RailItem],
        expanded: bool,
        height: f32,
        focused: impl Fn(RailItem) -> bool,
        selected: impl Fn(RailItem) -> bool,
    ) -> Self {
        let rows = items
            .iter()
            .map(|&item| {
                let action = ITEMS.iter().position(|&known| known == item);
                let action = action.expect("every panel item has a command");
                let (focused, selected) = (focused(item), selected(item));
                let touch = touch_sports(item, expanded);
                RailRow {
                    action: action as u32,
                    label: label(item).to_owned(),
                    icon: icon(item),
                    bottom: item.at_bottom(),
                    section: !matches!(
                        item,
                        RailItem::Search
                            | RailItem::Continue
                            | RailItem::Recent
                            | RailItem::Settings
                    ),
                    focused,
                    selected,
                    color: format!("#{:08x}", u32::from(item_color(kit, focused, selected))),
                    background: if focused {
                        format!("#{FOCUSED_CELL:06x}")
                    } else {
                        "transparent".to_owned()
                    },
                    height: button_height(height, touch),
                    side_margin: side_margin(touch),
                }
            })
            .collect();
        Self {
            expanded,
            scrolls: scrolls(),
            gap: size.px(ITEM_GAP).0,
            margin: ITEM_MARGIN,
            padding: ITEM_PADDING,
            radius: RADIUS,
            icon_size: height.min(ICON),
            text_size: text_size(size, height).0,
            font_family: crate::kit::fonts::SANS.to_owned(),
            rows,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phones_rail_fits_its_rows_or_shows_half_of_the_next() {
        // A short list, or an upright phone: every row at full size.
        assert_eq!(phone_item_height(225.0, 3, false), ITEM_H);
        assert_eq!(phone_item_height(500.0, 9, true), ITEM_H);
        // Phones on their side, 320 to 412 points high.
        for available in [190.0, 210.0, 225.0, 250.0, 276.0] {
            for count in [8, 9] {
                for sports in [false, true] {
                    let height = phone_item_height(available, count, sports);
                    let what = format!("{height} in {available} for {count}, {sports}");
                    assert!((PHONE_ITEM_H..=48.0).contains(&height), "{what}");
                    let pitch = height + ITEM_MARGIN * 2.0;
                    let taller = if sports {
                        super::super::ui_kit::TOUCH - height
                    } else {
                        0.0
                    };
                    let shown = ((available - taller) / pitch).fract();
                    assert!((0.4..=0.6).contains(&shown), "{shown} of a row: {what}");
                }
            }
        }
    }
}
