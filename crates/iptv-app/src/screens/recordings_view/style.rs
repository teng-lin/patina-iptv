//! Recording panels use flat, edge-to-edge rows and a quiet slate focus fill.
//! All text uses Patina's bundled type scale; no external UI assets are used.

use super::*;

pub(super) const PANEL: u32 = 0x2B343E;
const FOCUS: u32 = 0x414D57;
pub(super) const WINDOW: u32 = 0x222C36;
pub(super) const ROW_INSET: f32 = 24.0;
const ACTION_HEIGHT: f32 = 56.0;
pub(super) const PLAYING_GAP: f32 = 16.0;
pub(super) const PLAYING_ICON: f32 = 24.0;
pub(super) const RETIRED_VERTICAL_INSET: f32 = 12.0;
pub(super) const RETIRED_GAP: f32 = 6.0;

#[cfg(feature = "mixed-screens")]
pub(super) fn mixed_sections(size: Scale) -> model::pilot::RecordingsSectionStyle {
    use crate::kit::{
        fonts,
        ui_kit::icons::{self, Icon},
    };
    let text_color = format!("#{:06X}", crate::theme::LIST_TEXT);
    model::pilot::RecordingsSectionStyle {
        action_height: size.of(ACTION_HEIGHT),
        horizontal_inset: size.of(ROW_INSET),
        playing_gap: size.of(PLAYING_GAP),
        playing_icon_size: size.of(PLAYING_ICON),
        retired_vertical_inset: size.of(RETIRED_VERTICAL_INSET),
        retired_gap: size.of(RETIRED_GAP),
        font_family: fonts::SANS.to_owned(),
        body_size: size.text_px(fonts::LIST_SECONDARY).0,
        label_size: size.text_px(fonts::LIST_ITEM).0,
        caption_size: size.text_px(fonts::CAPTION).0,
        panel_color: format!("#{PANEL:06X}"),
        window_color: format!("#{WINDOW:06X}"),
        secondary_color: format!("#{:08X}", u32::from(ui_kit::secondary())),
        play_icon_markup: icons::markup(Icon::Play).replace("currentColor", &text_color),
        text_color,
    }
}

pub(super) fn row(size: Scale, height: f32, focused: impl Fn() -> bool + Copy + 'static) -> View {
    view()
        .min_h(move || size.px(height))
        .px(move || size.px(ROW_INSET))
        .justify_center()
        .bg(move || rgb(if focused() { FOCUS } else { PANEL }))
        .role(AccessibilityRole::Button)
        .accessibility_state(move || AccessibilityState {
            selected: focused(),
            ..Default::default()
        })
}

pub(super) fn action(
    touch: TouchHook,
    size: Scale,
    label: impl IntoReactive<SharedString>,
    focused: impl Fn() -> bool + Copy + 'static,
    act: impl Fn() + 'static,
) -> View {
    row(size, ACTION_HEIGHT, focused)
        .child(ui_kit::body(size, label).text_color(rgb(crate::theme::LIST_TEXT)))
        .on_press(move || {
            touch.notify();
            act();
        })
}

#[cfg(any(test, not(patina_embedded_ui)))]
pub(super) fn header(store: RecordingsStore, kit: Kit, size: Scale, title: &'static str) -> View {
    view()
        .flex_row()
        .items_center()
        .min_h(move || size.px(72.0))
        .px(move || size.px(24.0))
        .gap(move || size.px(16.0))
        .child(ui_kit::title(size, title).flex_1())
        .child(when(
            move || kit.back_controls(),
            move || {
                view()
                    .min_w(move || size.px(ui_kit::TOUCH))
                    .min_h(move || size.px(ui_kit::TOUCH))
                    .items_center()
                    .justify_center()
                    .role(AccessibilityRole::Button)
                    .label(tr("Close"))
                    .on_press(move || store.close())
                    .child(ui_kit::body(size, tr("Close")))
            },
        ))
}
