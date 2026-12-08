//! Shared layout for library setup, restore review, and startup recovery.

use nsh_core::prelude::*;

use crate::kit::facts::Kit;
use crate::kit::fonts::{LIBRARY_TITLE, LIST_SECONDARY, MEDIUM, SANS};
use crate::kit::scale::Scale;
use crate::kit::ui_kit::{self, FocusScroll};
use crate::theme::{BRIGHT_TEXT, RADIUS_LARGE};

pub(crate) use crate::kit::ui_kit::primary_button_kit as primary_kit;

const PANEL_WIDTH: f32 = 1120.0;
const MIN_SPLIT_WIDTH: f32 = 740.0;
const LINE_HEIGHT: f32 = 1.3;

fn split(size: Scale) -> bool {
    crate::kit::viewport::size().width.0 >= size.text_scaled(MIN_SPLIT_WIDTH)
}

pub(crate) fn frame_kit(
    kit: Kit,
    size: Scale,
    section: impl IntoReactive<SharedString>,
    scrolling: FocusScroll,
    content: impl IntoElement,
) -> View {
    view()
        .absolute()
        .inset_0()
        .pt_safe_area()
        .pb_safe_area()
        .px_safe_area()
        .bg(move || rgb(kit.with_theme(|theme| theme.background.window)))
        .child(
            view()
                .flex_1()
                .w_full()
                .max_w(move || size.px(PANEL_WIDTH))
                .self_center()
                .px(move || size.px(if split(size) { 48.0 } else { 20.0 }))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(move || size.px(12.0))
                        .py(move || size.px(22.0))
                        .child(
                            ui_kit::title(size, crate::kit::ui_kit::APP_NAME).font_weight(MEDIUM),
                        )
                        .child(ui_kit::body(size, section)),
                )
                .child(
                    scrolling.view().test_id("setup-scroll").flex_1().child(
                        view().pb(move || size.px(20.0)).child(
                            view()
                                .rounded(px(RADIUS_LARGE))
                                .p(move || size.px(if split(size) { 36.0 } else { 22.0 }))
                                .bg(move || rgb(kit.with_theme(|theme| theme.background.panel)))
                                .child(content),
                        ),
                    ),
                ),
        )
}

pub(crate) fn columns(size: Scale, intro: View, content: View) -> View {
    view()
        .gap(move || size.px(if split(size) { 48.0 } else { 22.0 }))
        .style_when(move || split(size), |style| style.flex_row().items_start())
        .child(intro.style_when(
            move || split(size),
            |style| style.flex_1().flex_grow(0.85).min_w(px(0.0)),
        ))
        .child(content.style_when(
            move || split(size),
            |style| style.flex_1().flex_grow(1.15).min_w(px(0.0)),
        ))
}

pub(crate) fn intro(
    size: Scale,
    title: impl IntoReactive<SharedString>,
    detail: impl IntoReactive<SharedString>,
) -> View {
    view()
        .gap(move || size.px(12.0))
        .child(heading(size, title))
        .child(paragraph(size, detail))
}

/// [`intro`]'s title alone.
pub(crate) fn heading(size: Scale, title: impl IntoReactive<SharedString>) -> Text {
    text(title)
        .role(AccessibilityRole::Header)
        .font_family(SANS)
        .font_weight(MEDIUM)
        .text_size(move || size.text_px(LIBRARY_TITLE))
        .text_color(rgb(BRIGHT_TEXT))
}

/// Body text that may wrap. Its lines are whole pixels high: a fractional
/// height can lose a pixel when its box is rounded, and with it the last line.
pub(crate) fn paragraph(size: Scale, content: impl IntoReactive<SharedString>) -> Text {
    ui_kit::body(size, content)
        .line_height(move || px((size.text_px(LIST_SECONDARY).0 * LINE_HEIGHT).ceil()))
}
