//! The secondary screens' building blocks (search, settings and its
//! editors, the add-playlist wizard and its text sheet, the playlists and
//! guide sources screens, the guide-data chooser, the choosers over
//! video): screen titles, section headings, body and caption lines,
//! buttons, tabs, action rows, text fields and cards, all in the lists'
//! type (`fonts.rs`), pitch and focus pill (`list_rows.rs`), scaled with
//! the desktop window (`scale.rs`). Sizes live here and in `fonts.rs`
//! only: `tests/app/type_drift.rs` fails on a literal text size elsewhere.

pub(crate) mod icons;

pub(crate) mod entry;
use crate::kit::i18n::tr;

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::kit::fonts::{CAPTION, LIST_ITEM, LIST_SECONDARY, MEDIUM, SANS, SECTION, TITLE};
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::scale::Scale;
use crate::theme::{FOCUS_ALPHA, LIST_TEXT, RADIUS, RADIUS_LARGE, RESTING_ALPHA};
use crate::tint;

/// The corner ‹'s distance from the header's left edge: 20 points into
/// the preview, plus the part of a leading inset `inset` that overlaps the
/// preview, kept inside a preview `preview_w` wide.
pub(crate) fn corner_back_left(inset: f32, preview_w: f32) -> f32 {
    use crate::kit::layout::PREVIEW_MARGIN;
    let wanted = 20.0 + (inset - PREVIEW_MARGIN).max(0.0);
    let last = PREVIEW_MARGIN + preview_w - crate::kit::ui_kit::TOUCH;
    wanted.min(last.max(PREVIEW_MARGIN))
}

pub(crate) fn back_chevron() -> ImageSrc {
    ImageSrc::svg_markup(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' width='24' height='24' \
         fill='none' stroke='currentColor' stroke-width='2.2' stroke-linecap='round' \
         stroke-linejoin='round'><path d='M15 4.5L7.5 12l7.5 7.5'/></svg>",
    )
}

/// A round ‹ for pointer and touch navigation: out of the
/// full-screen player, from the guide to its groups, from the groups to
/// the rail. `side` across on `bg`, its press reaching `slop` around it,
/// named `label` (VoiceOver, tests).
pub fn round_back(
    side: f32,
    slop: f32,
    bg: impl Fn() -> Rgba + 'static,
    label: impl Fn() -> &'static str + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    let chevron = back_chevron();
    round_icon(
        move || side,
        move || slop,
        bg,
        || rgb(WHITE),
        chevron,
        move || label().to_owned(),
        on_press,
    )
}

/// The ‹ at the top left of a library page. It closes the page, so that
/// stays its accessibility label.
pub(crate) fn corner_page_back(size: Scale, on_press: impl Fn() + 'static) -> View {
    corner_page_back_focused(size, || false, on_press)
}

/// [`corner_page_back`] on a page where the remote can rest on it.
pub(crate) fn corner_page_back_focused(
    size: Scale,
    focused: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    round_icon(
        move || size.of(TOUCH),
        || 0.0,
        move || {
            if focused() {
                rgb(crate::theme::FOCUSED_CELL)
            } else {
                tint(WHITE, RESTING_ALPHA)
            }
        },
        move || {
            rgb(if focused() {
                crate::theme::FOCUSED_TEXT
            } else {
                WHITE
            })
        },
        back_chevron(),
        || tr("Close").to_owned(),
        on_press,
    )
    .accessibility_state(move || AccessibilityState {
        selected: focused(),
        ..Default::default()
    })
}

/// A round ⋯ for pointer and touch: the menu that a remote's Menu key, a
/// long press or a right-click opens for what it sits beside, so no
/// action needs a shortcut. `side` across (it may follow the text it sits
/// in), its press reaching at least [`TOUCH`]; otherwise as [`round_back`].
pub fn round_more(
    side: impl Fn() -> f32 + Copy + 'static,
    bg: impl Fn() -> Rgba + 'static,
    label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    round_button(side, bg, || rgb(WHITE), icons::Icon::More, label, on_press)
}

/// A round icon button with a tap target of at least [`TOUCH`].
pub(crate) fn round_button(
    side: impl Fn() -> f32 + Copy + 'static,
    bg: impl Fn() -> Rgba + 'static,
    fg: impl Fn() -> Rgba + 'static,
    icon: icons::Icon,
    label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    let slop = move || ((TOUCH - side()) / 2.0).max(0.0);
    round_icon(side, slop, bg, fg, icons::src(icon), label, on_press)
}

pub(crate) fn round_icon(
    side: impl Fn() -> f32 + Copy + 'static,
    slop: impl Fn() -> f32 + 'static,
    bg: impl Fn() -> Rgba + 'static,
    fg: impl Fn() -> Rgba + 'static,
    icon: ImageSrc,
    label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    view()
        .role(AccessibilityRole::Button)
        .size(move || px(side()))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(move || px(side() / 2.0))
        .bg(bg)
        .hit_slop(move || EdgeInsets::all(px(slop())))
        .label(label)
        .on_press(on_press)
        .child(
            svg(icon)
                .size(move || px((side() * 0.55).round()))
                .text_color(fg),
        )
}

/// A button's or a tab's label: a list heading's size in Roboto Medium.
pub const BUTTON: f32 = SECTION;
/// The least height of anything tapped (dp at full size): buttons, tabs,
/// fields; rows keep theirs through their pitch (`list_rows.rs`).
pub const TOUCH: f32 = 48.0;

/// A window on a phone or tablet has to work by touch even after a key press.
pub(crate) fn touch_surface() -> bool {
    use nsh_core::platform::Idiom;
    matches!(idiom(), Idiom::Phone | Idiom::Pad) && !crate::kit::scale::tv()
}
/// A heading's row in a list (settings, the key list).
#[cfg(any(not(patina_embedded_ui), test))]
pub const HEADING_ROW: f32 = 40.0;
/// A row with three lines (a playlist, a guide source): name, summary,
/// status.
pub const ROW_THREE: f32 = 80.0;
/// Problems: a light red.
pub(crate) const APP_NAME: &str = "Patina";

pub use crate::theme::{ERROR, ERROR_FOCUSED};
/// A screen's margins (dp at full size).
pub const MARGIN_X: f32 = 48.0;
pub const MARGIN_Y: f32 = 24.0;

/// The checkbox used by playlist visibility rows.
pub(crate) fn playlist_checkbox_kit(
    kit: crate::kit::facts::Kit,
    size: Scale,
    shown: impl Fn() -> bool + Copy + 'static,
    checked: impl Fn() -> bool + Copy + 'static,
    mark: impl Fn() -> Mark + Copy + 'static,
) -> View {
    let side = move || size.px(if shown() { 22.0 } else { 0.0 });
    view()
        .w(side)
        .h(side)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .border(move || px(if shown() { 2.0 } else { 0.0 }))
        .border_color(move || mark().text())
        .bg(move || {
            if checked() {
                rgb(kit.with_theme(|t| t.accent.main))
            } else {
                tint(WHITE, 0)
            }
        })
        .child(
            list_rows::second(size, move || if checked() { "✓" } else { "" }, SANS)
                .text_color(rgb(WHITE)),
        )
}

const WHITE: u32 = 0xFFFFFF;
/// A button's fill at rest.
const BUTTON_ALPHA: u8 = RESTING_ALPHA * 2;

pub(crate) fn button_resting_fill() -> Rgba {
    tint(WHITE, BUTTON_ALPHA)
}

/// Secondary text's color (descriptions, hints, headings).
pub fn secondary() -> Rgba {
    Mark::Plain.secondary()
}

fn styled(size: Scale, content: impl IntoReactive<SharedString>, sp: f32) -> Text {
    text(content)
        .font_family(SANS)
        .text_size(move || size.text_px(sp))
}

/// A screen's, sheet's or dialog's title: the header's title size.
pub fn title(size: Scale, content: impl IntoReactive<SharedString>) -> Text {
    styled(size, content, TITLE)
        .number_of_lines(1)
        .text_color(rgb(LIST_TEXT))
}

/// The focused title in Movies and Shows.
pub fn library_title(size: Scale, content: impl IntoReactive<SharedString>) -> Text {
    styled(size, content, crate::kit::fonts::LIBRARY_TITLE)
        .font_weight(MEDIUM)
        .number_of_lines(1)
        .text_color(rgb(LIST_TEXT))
}

/// A dialog's question or title, with wrapping for narrow screens.
pub fn question(size: Scale, content: impl IntoReactive<SharedString>) -> Text {
    styled(size, content, TITLE).text_color(rgb(LIST_TEXT))
}

/// A section's heading ("Recent searches", a settings section): the
/// lists' heading size, in the secondary color.
pub fn heading(size: Scale, content: impl IntoReactive<SharedString>) -> Text {
    styled(size, content, SECTION).text_color(secondary())
}

/// A paragraph (what a dialog does, a description): an item's second
/// line's size, wrapping.
pub fn body(size: Scale, content: impl IntoReactive<SharedString>) -> Text {
    styled(size, content, LIST_SECONDARY).text_color(secondary())
}

/// Hints, status lines and badges.
pub fn caption(size: Scale, content: impl IntoReactive<SharedString>) -> Text {
    styled(size, content, CAPTION).text_color(secondary())
}

/// An item's label (a setting, an option, a field's value): one line at
/// the list item size.
pub fn label(size: Scale, content: impl IntoReactive<SharedString>) -> Text {
    list_rows::name(size, content).text_color(rgb(LIST_TEXT))
}

/// An item's second line (a value, a summary): one line.
pub fn detail(size: Scale, content: impl IntoReactive<SharedString>) -> Text {
    list_rows::second(size, content, SANS).text_color(secondary())
}

/// A button for views that hold read-only [`Kit`] and an explicit
/// [`TouchHook`].
pub(crate) fn button_kit(
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
    size: Scale,
    label: impl IntoReactive<SharedString>,
    focused: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    let mark = move || Mark::of(focused() && kit.keys_shown(), false);
    let label = label.into_reactive();
    let spoken = label.clone();
    view()
        .role(AccessibilityRole::Button)
        .accessible(true)
        .label(move || spoken.get().to_string())
        .min_h(move || px(size.whole(TOUCH)))
        .max_w(percentage(1.0))
        .px(move || size.px(20.0))
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .bg(move || button_fill(kit, mark(), false))
        .on_press(move || {
            touch.notify();
            on_press();
        })
        .child(
            styled(size, label, BUTTON)
                .font_weight(MEDIUM)
                .text_color(move || mark().text())
                .max_w(percentage(1.0))
                .text_center(),
        )
}

pub(crate) fn button_fill(kit: crate::kit::facts::Kit, mark: Mark, primary: bool) -> Rgba {
    match mark {
        Mark::Focused => Mark::Focused.bg(),
        _ if primary => rgb(kit.with_theme(|theme| theme.accent.main)),
        _ => button_resting_fill(),
    }
}

/// Primary action button styled with the theme accent color.
pub(crate) fn primary_button_kit(
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
    size: Scale,
    label: impl IntoReactive<SharedString>,
    focused: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    let label = label.into_reactive();
    let spoken = label.clone();
    let mark = move || Mark::of(focused() && kit.keys_shown(), false);
    view()
        .role(AccessibilityRole::Button)
        .accessible(true)
        .label(move || spoken.get().to_string())
        .min_h(move || px(size.whole(TOUCH)))
        .max_w(percentage(1.0))
        .px(move || size.px(20.0))
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .bg(move || button_fill(kit, mark(), true))
        .on_press(move || {
            touch.notify();
            on_press();
        })
        .child(
            styled(size, label, BUTTON)
                .font_weight(MEDIUM)
                .text_color(move || mark().text())
                .max_w(percentage(1.0))
                .text_center(),
        )
}

/// A form's scroll container. Logical D-pad focus must reveal its actual
/// measured control too; fixed row estimates fail with enlarged/wrapped text.
#[derive(Clone, Copy)]
pub(crate) struct FocusScroll {
    handle: ElementRef,
    offset: Signal<f32>,
}

impl FocusScroll {
    pub(crate) fn new() -> Self {
        Self {
            handle: element_ref(),
            offset: signal(0.0),
        }
    }

    pub(crate) fn view(self) -> Scroll {
        scroll()
            .element_ref(&self.handle)
            .on_scroll(move |e: &ScrollEvent| {
                self.offset.set(e.offset.y.0);
            })
    }

    pub(crate) fn scroll_by(self, delta: f32) {
        let offset = (self.offset.get_untracked() + delta).max(0.0);
        self.handle.scroll_to_offset(px(offset), false);
    }

    pub(crate) fn reset(self) {
        self.offset.set(0.0);
        self.handle.scroll_to_offset(px(0.0), false);
    }

    pub(crate) fn control(self, view: View, focused: impl Fn() -> bool + Copy + 'static) -> View {
        let control = element_ref();
        effect(move || {
            if focused() {
                self.reveal(control, focused);
            }
        });
        view.element_ref(&control)
            .on_layout(move |_: &Bounds<Points>| {
                if focused() {
                    self.reveal(control, focused);
                }
            })
    }

    fn reveal(self, control: ElementRef, focused: impl Fn() -> bool + 'static) {
        drop(spawn(async move {
            let Some(viewport) = self.handle.measure().await else {
                return;
            };
            let Some(item) = control.measure().await else {
                return;
            };
            if !focused() {
                return;
            }
            let top = item.page.y.0 - viewport.page.y.0;
            let delta = reveal_delta(top, item.frame.size.height.0, viewport.frame.size.height.0);
            if delta.abs() > 0.5 {
                let offset = (self.offset.get_untracked() + delta).max(0.0);
                self.offset.set(offset);
                self.handle.scroll_to_offset(px(offset), false);
            }
        }));
    }
}

fn reveal_delta(top: f32, height: f32, viewport: f32) -> f32 {
    if viewport <= 0.0 {
        return 0.0;
    }
    let bottom = top + height - viewport;
    // A taller control cannot fit wholly. Keep its already visible portion
    // instead of alternating between its top and bottom on later layout ticks.
    if height > viewport {
        if top > 0.0 { top } else { bottom.min(0.0) }
    } else if top < 0.0 {
        top
    } else {
        bottom.max(0.0)
    }
}

/// A tab or chip (search's Channels and Programs): the selected one in
pub(crate) fn tab_kit(
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
    size: Scale,
    label: impl IntoReactive<SharedString>,
    selected: impl Fn() -> bool + Copy + 'static,
    focused: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    let label = label.into_reactive();
    let spoken = label.clone();
    let pill = move || focused() && kit.keys_shown();
    view()
        .role(AccessibilityRole::Tab)
        .accessible(true)
        .label(move || spoken.get().to_string())
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..Default::default()
        })
        .min_h(move || px(size.whole(TOUCH)))
        .px(move || size.px(18.0))
        .justify_center()
        .rounded(px(RADIUS))
        .bg(move || {
            if pill() {
                Mark::Focused.bg()
            } else if selected() {
                Mark::Current.bg()
            } else {
                tint(WHITE, 0)
            }
        })
        .on_press(move || {
            touch.notify();
            on_press();
        })
        .child(
            styled(size, label, BUTTON)
                .number_of_lines(1)
                .font_weight(MEDIUM)
                .text_color(move || {
                    if pill() {
                        Mark::Focused.text()
                    } else if selected() {
                        rgb(kit.with_theme(|t| t.accent.light))
                    } else {
                        secondary()
                    }
                }),
        )
}

/// Action row styled with an explicit label color.
pub(crate) fn action_kit(
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
    size: Scale,
    label: impl IntoReactive<SharedString>,
    focused: impl Fn() -> bool + Copy + 'static,
    color: u32,
    on_press: impl Fn() + 'static,
) -> View {
    let label = label.into_reactive();
    let spoken = label.clone();
    let mark = move || Mark::of(focused() && kit.keys_shown(), false);
    list_rows::row(size, ROW, mark)
        .role(AccessibilityRole::Button)
        .accessible(true)
        .label(move || spoken.get().to_string())
        .on_press(move || {
            touch.notify();
            on_press();
        })
        .child(
            list_rows::name(size, label).text_color(move || match mark() {
                Mark::Focused => Mark::Focused.text(),
                _ => rgb(if color == WHITE { LIST_TEXT } else { color }),
            }),
        )
}

/// A field's padding above and below its line: with the item size's line
/// (about 1.2 × 20 sp) the field is [`TOUCH`] tall or more.
pub const FIELD_PAD_Y: f32 = 13.0;

/// A text field's type and box: the list item size, its padding making
/// it a touch target (no fixed height: the type sets it). The caller adds
/// its fill ([`field_fill_on`], or a sheet's border).
pub fn field(size: Scale, input: Input) -> Input {
    input
        .font_family(SANS)
        .text_size(move || size.text_px(LIST_ITEM))
        .text_color(rgb(LIST_TEXT))
        .placeholder_color(secondary())
        .px(move || size.px(14.0))
        .py(move || size.px(FIELD_PAD_Y))
        .rounded(px(RADIUS))
}

/// A field's light outline makes keyboard focus distinct from resting fills.
pub(crate) fn field_border_on(kit: crate::kit::facts::Kit, focused: bool) -> Rgba {
    tint(
        kit.with_theme(|t| t.accent.light),
        if focused && kit.keys_shown() { 255 } else { 0 },
    )
}

/// Opaque dark accent for focused input, subtle resting fill otherwise.
pub(crate) fn field_fill_on(kit: crate::kit::facts::Kit, focused: bool) -> Rgba {
    if focused && kit.keys_shown() {
        tint(kit.with_theme(|t| t.accent.main), FOCUS_ALPHA)
    } else {
        tint(WHITE, RESTING_ALPHA)
    }
}

/// Presentation shared by the mixed confirmation bodies.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct DialogButton {
    pub id: String,
    pub label: String,
    pub background: String,
    pub color: String,
    pub focused: bool,
    pub disabled: bool,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct DialogFrame {
    pub mount: u32,
    pub version: u32,
    pub title: String,
    pub body: String,
    pub font_family: String,
    pub title_size: f32,
    pub title_color: String,
    pub title_medium: bool,
    pub body_size: f32,
    pub body_color: String,
    pub button_size: f32,
    pub button_height: f32,
    pub button_padding: f32,
    pub button_radius: f32,
    pub gap: f32,
    pub action_gap: f32,
    pub action_top: f32,
    pub buttons: Vec<DialogButton>,
}

pub(crate) fn confirmation_frame(scrim_alpha: u8) -> View {
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .bg(crate::tint(0, scrim_alpha))
}

/// A dialog's or sheet's card, `width` dp wide at full size.
pub(crate) fn dialog_card_kit(kit: crate::kit::facts::Kit, size: Scale, width: f32) -> View {
    view()
        .w(move || size.px(width))
        .max_w(percentage(0.95))
        .px(move || size.px(28.0))
        .py(move || size.px(24.0))
        .gap(move || size.px(8.0))
        .rounded(px(RADIUS_LARGE))
        .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
}

pub(crate) fn card_kit(kit: crate::kit::facts::Kit, size: Scale, width: f32) -> View {
    view()
        .w(move || size.px(width))
        .max_w(percentage(0.95))
        .p(move || size.px(24.0))
        .rounded(move || size.px(16.0))
        .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
}

pub(crate) fn screen_kit(kit: crate::kit::facts::Kit, size: Scale) -> View {
    view()
        .absolute()
        .inset_0()
        .pt_safe_area()
        .px(move || size.px(MARGIN_X))
        .py(move || size.px(MARGIN_Y))
        .gap(move || size.px(12.0))
        .bg(move || rgb(kit.with_theme(|t| t.background.window)))
}

/// A screen's top line: the ‹ that closes it, for touch and pointer use, and
/// its title. The arrow keeps the corner place it has on the other pages.
pub(crate) fn header_kit(
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
    size: Scale,
    content: impl IntoReactive<SharedString>,
    on_close: impl Fn() + Copy + 'static,
) -> View {
    header_resting_kit(kit, touch, size, content, || false, on_close)
}

/// [`header_kit`] for a page that may have nothing else to focus. While
/// `resting`, its arrow shows to a remote too, with the focus on it.
pub(crate) fn header_resting_kit(
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
    size: Scale,
    content: impl IntoReactive<SharedString>,
    resting: impl Fn() -> bool + Copy + 'static,
    on_close: impl Fn() + Copy + 'static,
) -> View {
    let shown = move || kit.back_controls() || resting();
    let offset = move |by| size.px(if shown() { by } else { 0.0 });
    view()
        .flex_row()
        .items_center()
        .gap(move || size.px(12.0))
        .ml(move || offset(20.0 - MARGIN_X))
        .mt(move || offset(16.0 - MARGIN_Y))
        .child(when(shown, move || {
            corner_page_back_focused(
                size,
                move || kit.keys_shown() && resting(),
                move || {
                    touch.notify();
                    on_close();
                },
            )
        }))
        .child(title(size, content).flex_1())
}

/// How far a [`screen_kit`] page's top line moves so its arrow is at 20, 16.
pub(crate) fn corner_offset(kit: crate::kit::facts::Kit, size: Scale, by: f32) -> Points {
    size.px(if kit.back_controls() { by } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::fonts::{HEADER_BODY, HEADER_TIMES, HEADER_TITLE};

    #[test]
    fn revealing_a_tall_control_does_not_oscillate_between_edges() {
        assert_eq!(reveal_delta(40.0, 500.0, 300.0), 40.0);
        assert_eq!(reveal_delta(0.0, 500.0, 300.0), 0.0);
        assert_eq!(reveal_delta(-100.0, 500.0, 300.0), 0.0);
        assert_eq!(reveal_delta(-240.0, 500.0, 300.0), -40.0);
        assert_eq!(reveal_delta(-10.0, 40.0, 300.0), -10.0);
        assert_eq!(reveal_delta(280.0, 40.0, 300.0), 20.0);
    }

    #[test]
    fn the_kit_uses_the_lists_scale() {
        assert_eq!(TITLE, HEADER_TITLE);
        assert_eq!(BUTTON, HEADER_TIMES);
        assert_eq!(LIST_SECONDARY, HEADER_BODY);
        const {
            assert!(TOUCH >= 48.0 && HEADING_ROW < ROW && ROW_THREE > list_rows::ROW_TWO);
        };
        // A field: Roboto's line (≥ 1.17 × its size) and the padding.
        const {
            assert!(1.17 * LIST_ITEM + 2.0 * FIELD_PAD_Y >= TOUCH);
        };
    }
}
